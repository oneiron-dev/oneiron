//! The pack's tests through the Gate and the base host, in ONE test binary: a GCE-shaped stand-in on this
//! machine's loopback (`stand_in`), a small calling pack that offers gpu-jobs' port and calls each operation with
//! this pack named as its filler (`calling_pack`), and one test per sentence of the gate (`gate`).

mod calling_pack;
mod gate;
mod real_offerer;
mod stand_in;
