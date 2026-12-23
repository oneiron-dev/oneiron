//! The packs the program `oneiron` links ([`linked`]), compiled once. A pack's `forms` is generic: each program that names it
//! compiles a copy of that pack's form readers, unless a crate below it already did. The program, its examples and its tests
//! share this crate's copy. A test that names a pack's `forms` and nothing else of this crate says `use host_home as _;`.

pub mod linked;
pub mod training_serve;
