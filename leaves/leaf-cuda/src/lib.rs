//! The one place for CUDA in the tree.
//!
//! The crate loads the driver library ([`DRIVER_LIBRARY`]) at RUN time and speaks the driver API itself: a card
//! ([`Card`], its context), a [`Stream`], device buffers ([`Buffer`]), the load of a built [`Module`], a
//! [`Function`] by name, launch and wait, and the card's own time between [`Marks`] of a stream (CUDA events).
//! Nothing of CUDA is linked and nothing is looked for at build time, so the crate builds and its CPU-side tests
//! pass on a machine without a card or a driver; there, [`Card::open`] answers [`Refusal::NoDriver`] and nothing
//! panics.
//!
//! A module is handed in as BYTES with the arch it was built for ([`Module::new`]): PTX text or a cubin. The crate
//! does not know who compiled it. A module for another arch than the card's is refused before the driver is asked.
//! PTX text reaches the driver ending in one zero byte, and a load the driver refuses is answered with the driver's
//! own error log ([`Refusal::Load`], [`Module::load_with_log`]).
//!
//! The calls the crate takes from the driver are ONE table in `driver.rs` ([`DRIVER_CALLS`] lists its symbols): a
//! call is added by one line there.
//!
//! Every `unsafe` of the crate is in `driver.rs`, in one `impl`. What the crate gives out is safe to call: no raw
//! pointer, handle or device address of the driver is public, a device buffer holds plain numbers only
//! ([`Plain`]), and a launch whose arguments do not have the count and sizes the driver reports for the function is
//! refused before the driver is asked. A kernel that writes where it should not can spoil the numbers in device
//! buffers or make the driver refuse what follows; it cannot reach the host's memory.
//!
//! One thread owns a card and all that came from it (none of the types is `Send`).
//!
//! [`reference`] is the plain fp32 reference of the fused cross-entropy forward, the oracle of the kernels kept in
//! `components/`. [`parity`] judges a form of those kernels against it on the rows the form stored itself: the loss
//! buffer is filled with NaN before each launch, so a row the launch leaves alone fails.

mod driver;
mod module;
pub mod parity;
pub mod reference;
mod refusal;

pub use driver::{
    Arg, Buffer, Card, DRIVER_CALLS, DRIVER_LIBRARY, Function, Loaded, Marks, Plain, Shape, Stream,
};
pub use module::{Arch, Entry, Module};
pub use refusal::Refusal;
