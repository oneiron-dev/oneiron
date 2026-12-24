//! The core's port `store.tier_of` (objective 52, the first half of `a-program-names-the-tier-of-a-thing`): the core
//! asks which copies each of a page of its things is kept as, and is told a list of pairs for each, a packing and a
//! place. One pair is one copy.
//!
//! The port is [`PORT`], under the Store's own name, with one operation inside the vault's machines, [`PAGE`]: it
//! takes an [`Asked`] and answers a [`Told`]. The core offers it from its Store notion ([`port_decl`]) and asks it
//! (`core_gate::tier_of`); it knows no pack and no tier's name. A pack fills it with an entry that declares
//! `fills: store.tier_of store.tier_of.page`; nobody fills it, nothing moves. The forms are declared once here, as the
//! runner's are, so that the core and the pack that fills the port read one shape.
//!
//! What the forms can NOT say: a tier's name (the core is told pairs only), a move (who moves a copy, and when, is the
//! core's, and in this half a stand-in mover is told), or a place on another disk or machine (a pair is in memory or
//! in the vault's own folder on this disk).

use crate::declaration::{PortDecl, PortOperation, Reach};
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The port, under the Store's name.
pub const PORT: Name = Name::new("store.tier_of");
/// Its one operation: a page of things asked, the pairs of each told.
pub const PAGE: Name = Name::new("store.tier_of.page");
/// The form of what the core hands the port ([`Asked`]).
pub const ASKED: Name = Name::new("store.tier_asked");
/// The form of what the port answers ([`Told`]).
pub const TOLD: Name = Name::new("store.tier_told");

/// The most things one page holds. The core asks no page above it ([`Asked::fits`]).
pub const PAGE_MOST: usize = 1_000;

/// How one copy is packed: a codec at its level, in pieces of a size, and whether the World or the project a thing
/// sits in is packed with it as ONE UNIT that wakes whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Packing {
    pub codec: Codec,
    /// The codec's level (zstd: 1 to 22; not packed: 0).
    pub level: i32,
    /// The size of a piece, in bytes (not packed: 0, the thing whole).
    pub piece_bytes: u64,
    pub one_unit: bool,
}

/// The codec a copy is packed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Codec {
    /// Not packed.
    Plain,
    Zstd,
}

/// Where one copy is kept: in memory, or in the vault's own folder on this disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Spot {
    Memory,
    Folder,
}

/// One copy of a thing: how it is packed, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pair {
    pub packing: Packing,
    pub spot: Spot,
}

/// One thing of a page, as the Store sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    pub key: RowKey,
    pub kind: Name,
    /// Its bytes, not packed.
    pub bytes: u64,
    /// Since it was made, in milliseconds.
    pub age_ms: u64,
    /// Since its last use, in milliseconds: a pass over the whole vault, the mover and a check are no use.
    pub unused_ms: u64,
    /// Its World and its project.
    pub place: Place,
    /// The pairs it is kept at now: its tier, as the core knows it (by no name).
    pub kept: Vec<Pair>,
    /// A file (large bytes), and not the body of a row.
    pub file: bool,
    /// Its header says it is MADE FROM ROWS: it is made again from them, so no second copy of it is asked.
    pub made_from_rows: bool,
}

/// One place's size and how much of it is taken, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub spot: Spot,
    pub size: u64,
    pub fill: u64,
}

/// What the core hands the port: a page of things, and each place's size and fill.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub things: Vec<Thing>,
    pub spaces: Vec<Space>,
}

impl Asked {
    /// The page holds no more than [`PAGE_MOST`] things and names each once.
    pub fn fits(&self) -> bool {
        let mut keys: Vec<&RowKey> = self.things.iter().map(|thing| &thing.key).collect();
        keys.sort();
        keys.dedup();
        self.things.len() <= PAGE_MOST && keys.len() == self.things.len()
    }
}

/// What the port answers: for each thing of the page it names, the pairs it is to be kept at. A thing it does not
/// name stays as it is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub things: Vec<ToldThing>,
}

/// The pairs one thing is to be kept at, one copy each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldThing {
    pub key: RowKey,
    pub pairs: Vec<Pair>,
}

/// The core's declaration of the port: offered by its Store notion.
pub fn port_decl() -> PortDecl {
    PortDecl::new(PORT, ASKED, TOLD).with(PortOperation::new(PAGE, Reach::Inside, ASKED, TOLD))
}
